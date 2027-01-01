#ifndef PAPER_SETUP_MOTION_H
#define PAPER_SETUP_MOTION_H
#include <math.h>

/* Critically damped, analytically integrated motion. Retargeting keeps velocity,
 * so rapid mouse enter/leave doesn't restart an ease from rest or jump. */
typedef struct { float value, velocity; } UiMotion;
static float unit(float x){return x<0.0f?0.0f:x>1.0f?1.0f:x;}
static void motion_snap(UiMotion *m,float target){m->value=target;m->velocity=0.0f;}
static int motion_active(UiMotion m,float target){
    return fabsf(m.value-target)>0.001f||fabsf(m.velocity)>0.015f;
}
static int motion_step(UiMotion *m,float target,float dt,float omega,int immediate){
    target=unit(target);
    float old=m->value;
    if(immediate||!motion_active(*m,target)){motion_snap(m,target);return old!=target;}
    if(dt<=0.0f)return 0;
    float delta=m->value-target, rate=m->velocity+omega*delta;
    float decay=expf(-omega*dt);
    float next=target+(delta+rate*dt)*decay;
    float velocity=(m->velocity-omega*rate*dt)*decay;
    /* Stay between legal visual endpoints and don't overshoot the target. */
    if(next<0.0f||next>1.0f){
        motion_snap(m,unit(next));
    }else if((delta<0.0f&&next>target)||(delta>0.0f&&next<target)){
        motion_snap(m,target);
    }else{
        m->value=unit(next);m->velocity=velocity;
        if(!motion_active(*m,target))motion_snap(m,target);
    }
    return old!=m->value;
}
/* Symmetric acceleration/deceleration: zero endpoint velocity. */
static float page_curve(float t){t=unit(t);return t*t*(3.0f-2.0f*t);}
#endif
