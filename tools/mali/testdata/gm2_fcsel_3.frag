#version 100
/* gm2_fcsel_3 (plan #367 proto-fragcolor-lane; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction,
 * no glmark2 text). FS_OPERAND on an `if`-selected colour (cel fs fea0's specular step): the local colour of
 * gm2_fcsel_2, then under a second `if` a blend of it with a constant colour. */
precision mediump float;
varying vec3 Normal;
void main(void)
{
    vec4 c = vec4(0.0, 0.3, 0.0, 1.0);
    if (dot(Normal, Normal) >= 0.1)
        c = vec4(0.0, 0.6, 0.0, 1.0);
    if (Normal.z * Normal.z > 0.5)
        c = 0.7 * vec4(1.0, 1.0, 1.0, 0.7) + 0.3 * c;
    gl_FragColor = vec4(c.xyz, 1.0);
}
