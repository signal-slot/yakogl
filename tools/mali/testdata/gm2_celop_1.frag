#version 100
/* gm2_celop_1 (plan #508 study-op-cel; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction, no
 * glmark2 text). A local colour of constants set again under an `if` whose condition is the `&&` of two fp16
 * compares of varying lanes (cel fs fea0's specular condition, `iand` of two compares). */
precision mediump float;
varying vec3 Normal;
void main(void)
{
    vec4 c = vec4(0.0, 0.3, 0.0, 1.0);
    if (Normal.z > 0.0 && Normal.x * Normal.y > 0.25)
        c = vec4(0.0, 0.6, 0.0, 1.0);
    gl_FragColor = vec4(c.xyz, 1.0);
}
