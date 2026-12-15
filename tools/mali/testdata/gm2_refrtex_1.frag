/* gm2_refrtex_1 (tools/mali/drm_shim_ref.sh run --uniform-values, Mesa
 * 26.2.1; plan #508 study-tex-refract): a look-up at a coordinate computed
 * from refract(), beside a look-up at a varying's own sum (TEX_MULTI).
 * An original reduction, no glmark2 text. */
precision mediump float;
uniform sampler2D m0;
uniform sampler2D m1;
varying vec3 vn;
varying vec4 vp;
varying vec4 mc;
void main()
{
	vec3 r = refract(normalize(-vp.xyz), normalize(vn), 1.2);
	gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);
}
