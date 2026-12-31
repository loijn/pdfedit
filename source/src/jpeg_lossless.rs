// JPEG Huffman re-coding. Quantization tables, coefficients, scan structure,
// sampling, restart boundaries and application metadata are not changed.
// Unsupported or malformed bitstreams are deliberately left untouched.
use anyhow::{anyhow, bail, ensure, Context, Result};
use std::{cmp::Reverse, collections::BinaryHeap};

#[derive(Clone)]
struct Huff {
    count: [u8; 16],
    vals: Vec<u8>,
    enc: [u32; 256],
    fast: [u16; 256],
    min: [u32; 17],
    max: [u32; 17],
    offset: [usize; 17],
}
impl Huff {
    fn new(count: [u8; 16], vals: Vec<u8>) -> Result<Self> {
        ensure!(
            count.iter().map(|n| *n as usize).sum::<usize>() == vals.len()
                && !vals.is_empty()
                && vals.len() <= 256,
            "Invalid DHT"
        );
        let mut h = Self {
            count,
            vals,
            enc: [0; 256],
            fast: [0; 256],
            min: [0; 17],
            max: [u32::MAX; 17],
            offset: [0; 17],
        };
        let (mut code, mut pos) = (0u32, 0usize);
        for len in 1..=16 {
            let n = h.count[len - 1] as u32;
            ensure!(
                code + n < 1u32 << len,
                "Oversubscribed or all-ones JPEG code"
            );
            h.min[len] = code;
            h.offset[len] = pos;
            if n > 0 {
                h.max[len] = code + n - 1;
            }
            for i in 0..n {
                let sym = h.vals[pos];
                pos += 1;
                ensure!(h.enc[sym as usize] == 0, "Duplicate JPEG symbol");
                h.enc[sym as usize] = ((len as u32) << 16) | (code + i);
                if len <= 8 {
                    let start = ((code + i) << (8 - len)) as usize;
                    for x in start..start + (1 << (8 - len)) {
                        h.fast[x] = ((len as u16) << 8) | sym as u16;
                    }
                }
            }
            code = (code + n) << 1;
        }
        Ok(h)
    }
    fn symbol(&self, b: &mut Bits) -> Result<u8> {
        if b.fill(8)? {
            let x = self.fast[b.peek(8) as usize];
            if x != 0 {
                b.take((x >> 8) as u8);
                return Ok(x as u8);
            }
        }
        let mut code = 0;
        for len in 1..=16 {
            code = (code << 1) | b.read(1)?;
            if self.max[len] != u32::MAX && code >= self.min[len] && code <= self.max[len] {
                return Ok(self.vals[self.offset[len] + (code - self.min[len]) as usize]);
            }
        }
        bail!("Invalid JPEG Huffman code")
    }
    fn optimized(freq: &[u64; 256]) -> Result<Self> {
        // JPEG Annex K style length limiting, using a dummy symbol to reserve
        // the all-ones code. Assign the shortest lengths to most used symbols.
        let mut nodes: Vec<(Option<usize>, Option<usize>)> = Vec::new();
        let mut heap = BinaryHeap::new();
        let mut leaves = Vec::new();
        for (s, &f) in freq.iter().enumerate().chain(std::iter::once((256, &1u64))) {
            if f == 0 {
                continue;
            }
            let id = nodes.len();
            nodes.push((None, None));
            heap.push(Reverse((f, id)));
            leaves.push((s, f));
        }
        ensure!(leaves.len() >= 2, "Empty JPEG table");
        while heap.len() > 1 {
            let Reverse((a, x)) = heap.pop().unwrap();
            let Reverse((b, y)) = heap.pop().unwrap();
            let id = nodes.len();
            nodes.push((Some(x), Some(y)));
            heap.push(Reverse((a + b, id)));
        }
        let mut lens = [0usize; 258];
        let mut stack = vec![(heap.pop().unwrap().0 .1, 0usize)];
        while let Some((node, depth)) = stack.pop() {
            let (a, b) = nodes[node];
            if let (Some(a), Some(b)) = (a, b) {
                stack.push((a, depth + 1));
                stack.push((b, depth + 1));
            } else {
                lens[depth] += 1;
            }
        }
        for i in (17..lens.len()).rev() {
            while lens[i] > 0 {
                ensure!(lens[i] >= 2, "Invalid JPEG length adjustment");
                let j = (1..i - 1)
                    .rev()
                    .find(|&j| lens[j] > 0)
                    .context("JPEG length adjustment")?;
                lens[i] -= 2;
                lens[i - 1] += 1;
                lens[j] -= 1;
                lens[j + 1] += 2;
            }
        }
        let longest = (1..=16).rev().find(|&i| lens[i] > 0).unwrap();
        lens[longest] -= 1; // dummy symbol
        leaves.retain(|(s, _)| *s != 256);
        leaves.sort_unstable_by_key(|&(s, f)| (Reverse(f), s));
        let mut count = [0u8; 16];
        for i in 1..=16 {
            count[i - 1] = u8::try_from(lens[i])?;
        }
        Self::new(count, leaves.into_iter().map(|(s, _)| s as u8).collect())
    }
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    n: u8,
}
impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            n: 0,
        }
    }
    fn fill(&mut self, n: u8) -> Result<bool> {
        while self.n < n && self.pos < self.data.len() {
            let v = self.data[self.pos];
            self.pos += 1;
            if v == 255 {
                ensure!(self.data.get(self.pos) == Some(&0), "Invalid JPEG stuffing");
                self.pos += 1;
            }
            self.buf = (self.buf << 8) | v as u32;
            self.n += 8;
        }
        Ok(self.n >= n)
    }
    fn peek(&self, n: u8) -> u32 {
        (self.buf >> (self.n - n)) & ((1u32 << n) - 1)
    }
    fn take(&mut self, n: u8) {
        self.n -= n;
    }
    fn read(&mut self, n: u8) -> Result<u32> {
        if n == 0 {
            return Ok(0);
        }
        ensure!(n <= 16 && self.fill(n)?, "Truncated JPEG entropy");
        let x = self.peek(n);
        self.take(n);
        Ok(x)
    }
    fn finish(&self) -> Result<()> {
        ensure!(
            self.pos == self.data.len()
                && self.n < 8
                && (self.n == 0 || self.peek(self.n) == (1 << self.n) - 1),
            "Unexpected JPEG padding"
        );
        Ok(())
    }
}
struct Writer {
    buf: u32,
    n: u8,
    out: Vec<u8>,
}
impl Writer {
    fn new() -> Self {
        Self {
            buf: 0,
            n: 0,
            out: Vec::new(),
        }
    }
    fn write(&mut self, v: u32, n: u8) {
        self.buf = (self.buf << n) | v;
        self.n += n;
        while self.n >= 8 {
            self.n -= 8;
            let byte = (self.buf >> self.n) as u8;
            self.out.push(byte);
            if byte == 255 {
                self.out.push(0);
            }
        }
    }
    fn flush(&mut self) {
        if self.n != 0 {
            let pad = 8 - self.n;
            self.write((1 << pad) - 1, pad);
        }
    }
}
struct Entropy<'a, 'b> {
    r: Bits<'a>,
    old: &'b [Option<Huff>; 8],
    new: Option<&'b [Option<Huff>; 8]>,
    freq: &'b mut [[u64; 256]; 8],
    writer: Option<&'b mut Writer>,
}
impl Entropy<'_, '_> {
    fn symbol(&mut self, id: usize) -> Result<u8> {
        let s = self.old[id]
            .as_ref()
            .context("Missing JPEG table")?
            .symbol(&mut self.r)?;
        if let (Some(new), Some(w)) = (self.new, self.writer.as_deref_mut()) {
            let code = new[id].as_ref().context("Missing optimized table")?.enc[s as usize];
            ensure!(code != 0, "Missing optimized symbol");
            w.write(code & 65535, (code >> 16) as u8);
        } else {
            self.freq[id][s as usize] += 1;
        }
        Ok(s)
    }
    fn raw(&mut self, n: u8) -> Result<u32> {
        let v = self.r.read(n)?;
        if let Some(w) = self.writer.as_deref_mut() {
            w.write(v, n);
        }
        Ok(v)
    }
}
#[derive(Clone)]
struct Component {
    id: u8,
    h: usize,
    v: usize,
    stride: usize,
    bw: usize,
    bh: usize,
    mask: Vec<u64>,
}
struct Frame {
    progressive: bool,
    mw: usize,
    mh: usize,
    components: Vec<Component>,
}
impl Frame {
    fn parse(marker: u8, p: &[u8]) -> Result<Self> {
        ensure!(p.len() >= 6 && p[0] == 8, "Unsupported JPEG precision");
        let h = u16::from_be_bytes([p[1], p[2]]) as usize;
        let w = u16::from_be_bytes([p[3], p[4]]) as usize;
        let n = p[5] as usize;
        ensure!(
            (1..=4).contains(&n) && p.len() == 6 + 3 * n && w > 0 && h > 0,
            "Unsupported JPEG frame"
        );
        let maxh = p[7..]
            .iter()
            .step_by(3)
            .map(|x| (x >> 4) as usize)
            .max()
            .unwrap();
        let maxv = p[7..]
            .iter()
            .step_by(3)
            .map(|x| (x & 15) as usize)
            .max()
            .unwrap();
        ensure!(
            (1..=4).contains(&maxh) && (1..=4).contains(&maxv),
            "Invalid JPEG sampling"
        );
        let mw = w.div_ceil(8 * maxh);
        let mh = h.div_ceil(8 * maxv);
        let mut components = Vec::new();
        let mut blocks = 0;
        for c in p[6..].chunks_exact(3) {
            let (hs, vs) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
            ensure!(
                hs > 0 && vs > 0 && !components.iter().any(|v: &Component| v.id == c[0]),
                "Invalid JPEG component"
            );
            let stride = mw * hs;
            let count = stride * mh * vs;
            blocks += count;
            ensure!(
                blocks <= 8_000_000,
                "JPEG too large for entropy optimization"
            );
            components.push(Component {
                id: c[0],
                h: hs,
                v: vs,
                stride,
                bw: (w * hs).div_ceil(8 * maxh),
                bh: (h * vs).div_ceil(8 * maxv),
                mask: if marker == 0xc2 {
                    vec![0; count]
                } else {
                    vec![]
                },
            });
        }
        Ok(Self {
            progressive: marker == 0xc2,
            mw,
            mh,
            components,
        })
    }
}
#[derive(Clone, Copy)]
struct Select {
    c: usize,
    dc: usize,
    ac: usize,
}
struct Scan {
    sel: Vec<Select>,
    ss: usize,
    se: usize,
    ah: u8,
}
impl Scan {
    fn parse(f: &Frame, p: &[u8]) -> Result<Self> {
        ensure!(!p.is_empty(), "Missing JPEG scan");
        let n = p[0] as usize;
        ensure!(
            n > 0 && n <= f.components.len() && p.len() == 1 + 2 * n + 3,
            "Invalid JPEG scan"
        );
        let mut sel = Vec::new();
        for c in p[1..1 + 2 * n].chunks_exact(2) {
            let i = f
                .components
                .iter()
                .position(|v| v.id == c[0])
                .context("Missing JPEG component")?;
            let (dc, ac) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
            ensure!(
                dc < 4 && ac < 4 && !sel.iter().any(|s: &Select| s.c == i),
                "Invalid scan selector"
            );
            sel.push(Select {
                c: i,
                dc,
                ac: 4 + ac,
            });
        }
        let (ss, se, ah, al) = (
            p[1 + 2 * n] as usize,
            p[2 + 2 * n] as usize,
            p[3 + 2 * n] >> 4,
            p[3 + 2 * n] & 15,
        );
        if f.progressive {
            ensure!(
                ss <= se
                    && se < 64
                    && ((ss == 0 && se == 0) || (ss > 0 && n == 1))
                    && ah <= 13
                    && al <= 13
                    && (ah == 0 || ah == al + 1),
                "Invalid progressive scan"
            );
        } else {
            ensure!(
                ss == 0 && se == 63 && ah == 0 && al == 0,
                "Unsupported sequential scan"
            )
        }
        Ok(Self { sel, ss, se, ah })
    }
    fn block(
        &self,
        progressive: bool,
        s: Select,
        mask: &mut u64,
        e: &mut Entropy,
        eob: &mut usize,
    ) -> Result<()> {
        if !progressive || (self.ss == 0 && self.ah == 0) {
            let n = e.symbol(s.dc)?;
            ensure!(n <= 11, "Invalid DC symbol");
            e.raw(n)?;
        } else if self.ss == 0 {
            e.raw(1)?;
            return Ok(());
        }
        if progressive && self.ss == 0 {
            return Ok(());
        }
        let mut k = self.ss.max(1);
        if !progressive || self.ah == 0 {
            if progressive && *eob > 0 {
                *eob -= 1;
                return Ok(());
            }
            while k <= self.se {
                let t = e.symbol(s.ac)?;
                let r = (t >> 4) as usize;
                let n = t & 15;
                if n == 0 {
                    if r == 15 {
                        k += 16;
                        ensure!(k <= self.se + 1, "Invalid zero run");
                    } else {
                        if progressive {
                            *eob = (1usize << r) + e.raw(r as u8)? as usize - 1;
                        } else {
                            ensure!(r == 0, "Invalid sequential EOB");
                        }
                        break;
                    }
                } else {
                    ensure!(n <= 10, "Invalid AC symbol");
                    k += r;
                    ensure!(k <= self.se, "Invalid coefficient run");
                    e.raw(n)?;
                    if progressive {
                        *mask |= 1u64 << k;
                    }
                    k += 1;
                }
            }
        } else {
            if *eob == 0 {
                while k <= self.se {
                    let t = e.symbol(s.ac)?;
                    let mut r = (t >> 4) as usize;
                    let n = t & 15;
                    ensure!(n <= 1, "Invalid refinement symbol");
                    if n == 0 && r < 15 {
                        *eob = (1usize << r) + e.raw(r as u8)? as usize;
                        break;
                    }
                    if n == 1 {
                        e.raw(1)?;
                    } else {
                        r = 16;
                    }
                    let mut complete = false;
                    while k <= self.se {
                        if *mask & (1u64 << k) != 0 {
                            e.raw(1)?;
                            k += 1;
                        } else if r > 0 {
                            r -= 1;
                            k += 1;
                            if n == 0 && r == 0 {
                                complete = true;
                                break;
                            }
                        } else if n == 1 {
                            *mask |= 1u64 << k;
                            k += 1;
                            complete = true;
                            break;
                        } else {
                            bail!("Invalid refinement run")
                        }
                    }
                    ensure!(complete, "Invalid refinement coefficient");
                }
            }
            if *eob > 0 {
                while k <= self.se {
                    if *mask & (1u64 << k) != 0 {
                        e.raw(1)?;
                    }
                    k += 1;
                }
                *eob -= 1;
            }
        }
        Ok(())
    }
}
struct Segment<'a> {
    data: &'a [u8],
    rst: Option<u8>,
}
fn entropy_segments(data: &[u8], mut pos: usize) -> Result<(Vec<Segment<'_>>, usize)> {
    let mut start = pos;
    let mut seg = Vec::new();
    while pos < data.len() {
        if data[pos] != 255 {
            pos += 1;
            continue;
        }
        let at = pos;
        pos += 1;
        while data.get(pos) == Some(&255) {
            pos += 1;
        }
        let marker = *data.get(pos).context("Truncated JPEG marker")?;
        if marker == 0 {
            ensure!(pos == at + 1, "Invalid JPEG stuffing");
            pos += 1;
            continue;
        }
        if (0xd0..=0xd7).contains(&marker) {
            ensure!(seg.len() < 8_000_000, "Too many JPEG restart markers");
            seg.push(Segment {
                data: &data[start..at],
                rst: Some(marker),
            });
            pos += 1;
            start = pos;
        } else {
            seg.push(Segment {
                data: &data[start..at],
                rst: None,
            });
            return Ok((seg, at));
        }
    }
    bail!("Unterminated JPEG scan")
}
fn run_scan(
    f: &mut Frame,
    scan: &Scan,
    segments: &[Segment],
    restart: usize,
    old: &[Option<Huff>; 8],
    new: Option<&[Option<Huff>; 8]>,
    freq: &mut [[u64; 256]; 8],
    mut writer: Option<&mut Writer>,
) -> Result<()> {
    let inter = scan.sel.len() > 1;
    let c = &f.components[scan.sel[0].c];
    let (mw, mh) = if inter { (f.mw, f.mh) } else { (c.bw, c.bh) };
    let total = mw * mh;
    let interval = if restart == 0 { total } else { restart };
    ensure!(
        total > 0 && segments.len() == total.div_ceil(interval),
        "JPEG restart count mismatch"
    );
    let progressive = f.progressive;
    let mut mcu = 0;
    for (i, seg) in segments.iter().enumerate() {
        let end = (mcu + interval).min(total);
        let mut eob = 0usize;
        let mut e = Entropy {
            r: Bits::new(seg.data),
            old,
            new,
            freq,
            writer: writer.as_deref_mut(),
        };
        while mcu < end {
            let x = mcu % mw;
            let y = mcu / mw;
            for &s in &scan.sel {
                let c = &mut f.components[s.c];
                let (h, v) = if inter { (c.h, c.v) } else { (1, 1) };
                for by in 0..v {
                    for bx in 0..h {
                        let idx = (y * v + by) * c.stride + x * h + bx;
                        let mut dummy = 0;
                        let mask = if progressive {
                            c.mask.get_mut(idx).context("JPEG coefficient index")?
                        } else {
                            &mut dummy
                        };
                        scan.block(progressive, s, mask, &mut e, &mut eob)?;
                    }
                }
            }
            mcu += 1;
        }
        ensure!(eob == 0, "JPEG EOB run across restart/end");
        e.r.finish()?;
        if let Some(w) = writer.as_deref_mut() {
            w.flush();
            if let Some(r) = seg.rst {
                w.out.extend_from_slice(&[255, r]);
            }
        }
        if i + 1 < segments.len() {
            ensure!(
                seg.rst == Some(0xd0 + (i % 8) as u8),
                "Invalid restart sequence"
            );
        } else {
            ensure!(seg.rst.is_none(), "Unexpected JPEG restart");
        }
    }
    Ok(())
}
fn segment(out: &mut Vec<u8>, marker: u8, p: &[u8]) -> Result<()> {
    let len = u16::try_from(p.len() + 2)?;
    out.extend_from_slice(&[255, marker]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(p);
    Ok(())
}
fn same_table(a: &Huff, b: &Huff) -> bool {
    a.count == b.count && a.vals == b.vals
}
fn changed_tables(active: &[Option<Huff>; 8], next: &[Option<Huff>; 8]) -> Vec<u8> {
    let mut dht = Vec::new();
    for i in 0..8 {
        if let Some(t) = &next[i] {
            if active[i].as_ref().is_some_and(|a| same_table(a, t)) {
                continue;
            }
            dht.push(((i / 4 * 16) + (i % 4)) as u8);
            dht.extend_from_slice(&t.count);
            dht.extend_from_slice(&t.vals);
        }
    }
    dht
}
pub fn optimize(data: &[u8]) -> Result<Option<Vec<u8>>> {
    ensure!(data.starts_with(&[255, 0xd8]), "Not JPEG");
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..2]);
    let mut pos = 2;
    let mut frame = None;
    let mut tables: [Option<Huff>; 8] = std::array::from_fn(|_| None);
    let mut active: [Option<Huff>; 8] = std::array::from_fn(|_| None);
    let mut restart = 0;
    let mut scans = 0;
    while pos < data.len() {
        let at = pos;
        ensure!(data[pos] == 255, "Invalid JPEG marker");
        while data.get(pos) == Some(&255) {
            pos += 1;
        }
        let marker = *data.get(pos).context("Truncated JPEG marker")?;
        pos += 1;
        if marker == 0xd9 {
            // Do not move data for motion photos, secondary images, or trailing payloads.
            ensure!(
                pos == data.len() && scans > 0,
                "JPEG trailing payload or missing image"
            );
            out.extend_from_slice(&data[at..pos]);
            return Ok((out.len() < data.len()).then_some(out));
        }
        ensure!(
            !matches!(marker, 0x00 | 0x01 | 0xd0..=0xd8),
            "Unsupported standalone marker"
        );
        let len = u16::from_be_bytes(
            data.get(pos..pos + 2)
                .context("Truncated JPEG length")?
                .try_into()?,
        ) as usize;
        ensure!(len >= 2, "Invalid JPEG length");
        let end = pos.checked_add(len).context("JPEG length overflow")?;
        let p = data.get(pos + 2..end).context("Truncated JPEG segment")?;
        pos = end;
        match marker {
            0xc0 | 0xc1 | 0xc2 => {
                ensure!(frame.is_none(), "Multiple JPEG frames");
                frame = Some(Frame::parse(marker, p)?);
                out.extend_from_slice(&data[at..end]);
            }
            0xc4 => {
                let mut i = 0;
                while i < p.len() {
                    let head = p.get(i..i + 17).context("Truncated DHT")?;
                    let id = (((head[0] >> 4) as usize) * 4) + (head[0] & 15) as usize;
                    ensure!(
                        head[0] >> 4 <= 1 && head[0] & 15 < 4,
                        "Invalid Huffman table ID"
                    );
                    let count: [u8; 16] = head[1..].try_into()?;
                    let n = count.iter().map(|&x| x as usize).sum::<usize>();
                    let vals = p
                        .get(i + 17..i + 17 + n)
                        .context("Truncated DHT values")?
                        .to_vec();
                    tables[id] = Some(Huff::new(count, vals)?);
                    i += 17 + n;
                }
            }
            0xdd => {
                ensure!(p.len() == 2, "Invalid DRI");
                restart = u16::from_be_bytes(p.try_into()?) as usize;
                out.extend_from_slice(&data[at..end]);
            }
            0xda => {
                scans += 1;
                ensure!(scans <= 256, "Too many JPEG scans");
                let f = frame.as_mut().context("Missing JPEG frame")?;
                let scan = Scan::parse(f, p)?;
                let (segments, next) = entropy_segments(data, pos)?;
                // First pass counts symbols; second pass replays identical raw bits.
                // Clone masks only for progressive AC scans, which change nonzero state.
                let saved = if f.progressive && scan.ss > 0 {
                    Some(f.components[scan.sel[0].c].mask.clone())
                } else {
                    None
                };
                let mut freq = [[0u64; 256]; 8];
                run_scan(f, &scan, &segments, restart, &tables, None, &mut freq, None)?;
                let mut new: [Option<Huff>; 8] = std::array::from_fn(|_| None);
                let mut old_used: [Option<Huff>; 8] = std::array::from_fn(|_| None);
                let mut changes = false;
                for i in 0..8 {
                    if freq[i].iter().any(|&n| n > 0) {
                        let original = tables[i].as_ref().context("Missing original table")?;
                        let t = Huff::optimized(&freq[i]).unwrap_or_else(|_| original.clone());
                        // Avoid extra passes for identical Huffman codes.
                        changes |= !same_table(original, &t);
                        old_used[i] = Some(original.clone());
                        new[i] = Some(t);
                    }
                }
                let old_header = changed_tables(&active, &old_used);
                let new_header = changed_tables(&active, &new);
                let mut use_new = false;
                let mut w = Writer::new();
                if changes {
                    if let Some(saved) = saved {
                        f.components[scan.sel[0].c].mask = saved;
                    }
                    run_scan(
                        f,
                        &scan,
                        &segments,
                        restart,
                        &tables,
                        Some(&new),
                        &mut freq,
                        Some(&mut w),
                    )?;
                    let header_size = |h: &Vec<u8>| if h.is_empty() { 0 } else { h.len() + 4 };
                    use_new = w.out.len() + header_size(&new_header)
                        < next - end + header_size(&old_header);
                }
                let (header, chosen, encoded) = if use_new {
                    (new_header, new, w.out.as_slice())
                } else {
                    (old_header, old_used, &data[end..next])
                };
                if !header.is_empty() {
                    segment(&mut out, 0xc4, &header)?;
                }
                for (i, t) in chosen.into_iter().enumerate() {
                    if t.is_some() {
                        active[i] = t;
                    }
                }
                out.extend_from_slice(&data[at..end]);
                out.extend_from_slice(encoded);
                pos = next;
            }
            0xdb | 0xfe => out.extend_from_slice(&data[at..end]),
            0xe0..=0xef => {
                ensure!(
                    !(marker == 0xe2 && p.starts_with(b"MPF\0")) && marker != 0xeb,
                    "JPEG auxiliary or authenticity data"
                );
                out.extend_from_slice(&data[at..end]);
            }
            _ => return Err(anyhow!("Unsupported JPEG marker {marker:02x}")),
        }
    }
    bail!("Missing JPEG end")
}
