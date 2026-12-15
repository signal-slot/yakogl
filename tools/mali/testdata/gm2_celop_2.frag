#version 100
/* gm2_celop_2 (plan #508 study-op-cel; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction, no
 * glmark2 text). The blend of gm2_fcsel_3 (a constant colour mixed into the local) under an `if` whose condition
 * is the `&&` of two fp16 compares of varying lanes. */
precision mediump float;
varying vec3 Normal;
void main(void)
{
    vec4 c = vec4(0.0, 0.3, 0.0, 1.0);
    if (dot(Normal, Normal) >= 0.1)
        c = vec4(0.0, 0.6, 0.0, 1.0);
    if (Normal.z > 0.0 && Normal.x * Normal.y > 0.25)
        c = 0.7 * vec4(1.0, 1.0, 1.0, 0.7) + 0.3 * c;
    gl_FragColor = vec4(c.xyz, 1.0);
}
