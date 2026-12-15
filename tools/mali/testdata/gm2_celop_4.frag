#version 100
/* gm2_celop_4 (plan #508 study-op-cel; tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; an original reduction, no
 * glmark2 text). Cel fs fea0's shape in the large: three thresholds on lit arithmetic (a point light's
 * attenuation, a facing ratio, a specular power) select a toon colour, the last one under the `&&` of two
 * compares and blending the colour with white. */
precision mediump float;
varying vec3 Nrm;
varying vec4 Eye;
void main(void)
{
    vec3 toLight = vec3(2.0, 5.0, 3.0) - Eye.xyz;
    vec3 n = normalize(Nrm);
    vec3 l = normalize(toLight);
    vec3 e = normalize(-Eye.xyz);
    float lambert = dot(n, l);
    float lit = max(lambert, 0.0);
    float fall = 6.0 / length(toLight);
    vec4 tone = vec4(0.0, 0.25, 0.0, 1.0);
    if (fall * lit >= 0.2)
        tone = vec4(0.0, 0.5, 0.0, 1.0);
    if (dot(e, n) < mix(0.15, 0.35, lit))
        tone = vec4(0.0, 0.0, 0.0, 1.0);
    float spec = pow(max(dot(reflect(-l, n), e), 0.0), 8.0);
    if (lambert > 0.0 && fall * spec > 0.6)
        tone = 0.8 * vec4(1.0) + 0.2 * tone;
    gl_FragColor = vec4(tone.xyz, 1.0);
}
