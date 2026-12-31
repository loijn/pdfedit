use lopdf::{dictionary, Document, Object, Stream};
use paperflow::engine::{page_range, run, Job, Operation};
use std::path::Path;
use tempfile::tempdir;
fn fixture(path: &Path, count: usize) {
    let mut d = Document::with_version("1.7");
    let pages = d.new_object_id();
    let mut kids = Vec::new();
    for i in 0..count {
        let content = Stream::new(
            dictionary! {},
            format!("0.5 0 0 rg {} 20 30 30 re f\n", i * 10 + 10).into_bytes(),
        );
        let stream = d.add_object(content);
        let page = d.add_object(dictionary! {"Type"=>"Page","Parent"=>pages,"Contents"=>stream});
        kids.push(Object::Reference(page));
    }
    // Inherited page attributes, important in real-world PDFs.
    d.objects.insert(pages,Object::Dictionary(dictionary!{"Type"=>"Pages","Kids"=>Object::Array(kids),"Count"=>count as i64,
        "MediaBox"=>Object::Array(vec![0.into(),0.into(),200.into(),200.into()]),"Resources"=>dictionary!{},"Rotate"=>90}));
    let root = d.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    d.trailer.set("Root", root);
    d.save(path).unwrap();
}
#[test]
fn range_validation() {
    assert_eq!(page_range("4,2,2,1-2", 4).unwrap(), vec![3, 1, 0]);
    assert_eq!(page_range("even,3", 4).unwrap(), vec![1, 3, 2]);
    assert!(page_range("0", 4).is_err());
    assert!(page_range("9-10", 4).is_err());
}
#[test]
fn assemble_rotate_and_no_clobber() {
    let temp = tempdir().unwrap();
    let a = temp.path().join("a.pdf");
    let b = temp.path().join("b.pdf");
    fixture(&a, 3);
    fixture(&b, 2);
    let output = temp.path().join("merged.pdf");
    let job = Job {
        files: vec![a.clone(), b],
        output: output.clone(),
        operation: Operation::Merge {
            file_bookmarks: true,
            table_of_contents: false,
            preserve_metadata: true,
        },
    };
    let report = run(job.clone(), |_| {}).unwrap();
    assert_eq!(report.pages, 5);
    assert!(run(job, |_| {}).is_err());
    let merged = Document::load(&output).unwrap();
    assert_eq!(merged.get_pages().len(), 5);
    assert!(merged.catalog().unwrap().has(b"Outlines"));
    for id in merged.get_pages().into_values() {
        let page = merged.get_dictionary(id).unwrap();
        assert!(page.has(b"MediaBox") && page.has(b"Resources"));
        assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    }
    let rot = temp.path().join("rotated.pdf");
    run(
        Job {
            files: vec![a],
            output: rot.clone(),
            operation: Operation::Rotate {
                pages: "2".into(),
                degrees: 90,
            },
        },
        |_| {},
    )
    .unwrap();
    let rotated = Document::load(rot).unwrap();
    assert_eq!(
        rotated
            .get_dictionary(rotated.get_pages()[&2])
            .unwrap()
            .get(b"Rotate")
            .unwrap()
            .as_i64()
            .unwrap(),
        180
    );
}

#[test]
fn natural_filename_order() {
    let mut names = vec![
        "10.pdf",
        "4.pdf",
        "11.pdf",
        "1.pdf",
        "2.pdf",
        "0002.pdf",
        "file20.pdf",
        "file3.pdf",
    ];
    names.sort_by(|a, b| paperflow::engine::natural_cmp(a, b));
    assert_eq!(
        names,
        vec![
            "1.pdf",
            "2.pdf",
            "0002.pdf",
            "4.pdf",
            "10.pdf",
            "11.pdf",
            "file3.pdf",
            "file20.pdf"
        ]
    );
}

#[test]
fn bookmark_preview_uses_same_cuts_as_split() {
    let temp = tempdir().unwrap();
    let a = temp.path().join("a.pdf");
    let b = temp.path().join("b.pdf");
    fixture(&a, 3);
    fixture(&b, 2);
    let merged = temp.path().join("merge.pdf");
    run(
        Job {
            files: vec![a, b],
            output: merged.clone(),
            operation: Operation::Merge {
                file_bookmarks: true,
                table_of_contents: false,
                preserve_metadata: true,
            },
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        paperflow::engine::bookmark_preview(&merged, 1).unwrap(),
        vec![0, 3, 5]
    );
    let out = temp.path().join("parts");
    std::fs::create_dir(&out).unwrap();
    let report = run(
        Job {
            files: vec![merged],
            output: out,
            operation: Operation::SplitBookmarks { level: 1 },
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        report
            .files
            .iter()
            .map(|p| Document::load(p).unwrap().get_pages().len())
            .collect::<Vec<_>>(),
        vec![3, 2]
    );
}

#[cfg(not(windows))]
#[test]
fn high_zoom_crop_is_sharp_and_matches_the_full_render() {
    use paperflow::preview_pdf::{resolve_detail, Region, Renderer, DETAIL_SAMPLES};
    let temp = tempdir().unwrap();
    let path = temp.path().join("detail.pdf");
    fixture(&path, 1);
    let renderer = Renderer::open(&path).unwrap();
    let region = Region {
        full: [600, 600],
        origin: [0, 0],
        size: [600, 600],
    };
    let full = resolve_detail(
        renderer.render(0, 600 * DETAIL_SAMPLES).unwrap(),
        region,
        region,
        DETAIL_SAMPLES,
    )
    .unwrap();
    let crop = Region {
        full: [600, 600],
        origin: [90, 70],
        size: [260, 280],
    };
    let detail = renderer.render_region(0, crop).unwrap();
    let expected = image::imageops::crop_imm(&full, 90, 70, 260, 280).to_image();
    let mean = detail
        .as_raw()
        .iter()
        .zip(expected.as_raw())
        .map(|(&a, &b)| a.abs_diff(b) as u64)
        .sum::<u64>() as f64
        / detail.as_raw().len() as f64;
    assert!(mean < 1.0, "crop differs from the full page: {mean}");
    let far = Region {
        full: [12000, 12000],
        origin: [420, 9000],
        size: [512, 512],
    };
    let im = renderer.render_region(0, far).unwrap();
    assert_eq!(im.dimensions(), (512, 512));
}
