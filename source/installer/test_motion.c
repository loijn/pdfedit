#include "setup_motion.h"
#include <assert.h>
#include <stdio.h>
static void test_timing(void){
    UiMotion a={0},b={0};
    for(int i=0;i<10;i++) motion_step(&a,1,.016f,29,0);
    for(int i=0;i<20;i++) motion_step(&b,1,.008f,29,0);
    assert(fabsf(a.value-b.value)<0.0003f);
    assert(a.value>0.92f&&a.value<1.0f);
}
static void test_interrupt(void){
    UiMotion m={0};
    motion_step(&m,1,.04f,29,0);
    float before=m.value;
    motion_step(&m,0,0,29,0);
    assert(m.value==before);
    for(int i=0;i<100;i++){
        motion_step(&m,i%4<2?1.0f:0.0f,.011f,29,0);
        assert(isfinite(m.value)&&m.value>=0.0f&&m.value<=1.0f);
    }
    for(int i=0;i<100;i++)motion_step(&m,0,.016f,29,0);
    assert(m.value==0.0f&&m.velocity==0.0f);
}
static void test_reduced_motion(void){
    UiMotion m={0};motion_step(&m,1,.001f,29,1);assert(m.value==1&&m.velocity==0);
    motion_step(&m,0,.001f,29,1);assert(m.value==0&&m.velocity==0);
}
static void test_curve(void){
    assert(page_curve(0)==0&&page_curve(1)==1);
    assert(fabsf(page_curve(.25)+page_curve(.75)-1.0f)<0.00001f);
    float last=0;
    for(int i=0;i<=100;i++){
        float v=page_curve(i/100.0f);assert(v>=last&&v<=1);last=v;
    }
}
int main(void){test_timing();test_interrupt();test_reduced_motion();test_curve();puts("4 installer motion tests passed");return 0;}
