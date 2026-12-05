#version 100
/* gm2_fcsel_5 (plan #367 proto-fragcolor-lane; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction,
 * no glmark2 text). Cel fs fea0's colour chain whole: the local colour of gm2_fcsel_4 (two `if`s that set it to
 * constants), then under a third `if` the blend of gm2_fcsel_3. */
precision mediump float;
varying vec3 Normal;
void main(void)
{
    vec4 c = vec4(0.0, 0.3, 0.0, 1.0);
    if (dot(Normal, Normal) >= 0.1)
        c = vec4(0.0, 0.6, 0.0, 1.0);
    if (Normal.z * Normal.z > 0.5)
        c = vec4(0.0, 0.0, 0.0, 1.0);
    if (Normal.z * Normal.z * Normal.z > 0.25)
        c = 0.7 * vec4(1.0, 1.0, 1.0, 0.7) + 0.3 * c;
    gl_FragColor = vec4(c.xyz, 1.0);
}
