#version 100
/* gm2_fcsel_4 (plan #367 proto-fragcolor-lane; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction,
 * no glmark2 text). FRAGCOLOR_LANE in cel fs fea0's diffuse and outline steps: the local colour of gm2_fcsel_2,
 * set again to a third constant under a second `if` on a computed fp16 compare. */
precision mediump float;
varying vec3 Normal;
void main(void)
{
    vec4 c = vec4(0.0, 0.3, 0.0, 1.0);
    if (dot(Normal, Normal) >= 0.1)
        c = vec4(0.0, 0.6, 0.0, 1.0);
    if (Normal.z * Normal.z > 0.5)
        c = vec4(0.0, 0.0, 0.0, 1.0);
    gl_FragColor = vec4(c.xyz, 1.0);
}
