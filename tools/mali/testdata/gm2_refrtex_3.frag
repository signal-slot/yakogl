/* gm2_refrtex_3 (tools/mali/drm_shim_ref.sh run --uniform-values, Mesa
 * 26.2.1; plan #508 study-tex-refract): gm2_refrtex_2's two look-ups, then
 * a third at refract() of the second one's position by its texel's vector,
 * with the reciprocal of the first ratio (TEX_MULTI, TEX_DEPENDENT).
 * An original reduction, no glmark2 text. */
precision mediump float;
uniform sampler2D m0;
uniform sampler2D m1;
uniform sampler2D m2;
varying vec3 vn;
varying vec4 vp;
varying vec4 mc;
const float k = 1.2;
void main()
{
	vec3 r = refract(normalize(-vp.xyz), normalize(vn), k);
	vec3 p = mc.xyz / mc.w + r;
	float d = texture2D(m0, p.st * 0.5 + 0.5).x;
	vec3 q = vp.xyz + r * d;
	vec3 n = texture2D(m1, q.st * 0.5 + 0.5).xyz;
	vec3 s = refract(q, n, 1.0 / k);
	gl_FragColor = texture2D(m2, s.st * 0.5 + 0.5);
}
