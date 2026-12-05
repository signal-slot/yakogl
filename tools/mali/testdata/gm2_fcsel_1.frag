#version 100
/* gm2_fcsel_1 (plan #367 proto-fragcolor-lane; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction,
 * no glmark2 text). FRAGCOLOR_LANE, its smallest form: gl_FragColor written in both arms of an `if` on a computed
 * fp16 compare, the two colours apart in one lane. */
precision mediump float;
varying vec3 Normal;
void main(void)
{
    if (dot(Normal, Normal) >= 0.1)
        gl_FragColor = vec4(0.0, 0.6, 0.0, 1.0);
    else
        gl_FragColor = vec4(0.0, 0.3, 0.0, 1.0);
}
