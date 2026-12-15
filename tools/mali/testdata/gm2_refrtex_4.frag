/* gm2_refrtex_4 (tools/mali/drm_shim_ref.sh run --uniform-values, Mesa
 * 26.2.1; plan #508 study-tex-refract): gm2_refrtex_3's chain of three
 * look-ups plus a specular term from reflect() and pow() added to the last
 * texel, with a constant light position (TEX_MULTI beside other fp16
 * arithmetic).
 * An original reduction, no glmark2 text. */
precision mediump float;
uniform sampler2D m0;
uniform sampler2D m1;
uniform sampler2D m2;
varying vec3 vn;
varying vec4 vp;
varying vec4 mc;
const float k = 1.2;
const vec4 lp = vec4(2.0, 1.0, 1.0, 1.0);
void main()
{
	vec3 e = normalize(-vp.xyz);
	vec3 nn = normalize(vn);
	vec3 r = refract(e, nn, k);
	vec3 p = mc.xyz / mc.w + r;
	float d = texture2D(m0, p.st * 0.5 + 0.5).x;
	vec3 q = vp.xyz + r * d;
	vec3 n = texture2D(m1, q.st * 0.5 + 0.5).xyz;
	vec3 s = refract(q, n, 1.0 / k);
	vec4 c = texture2D(m2, s.st * 0.5 + 0.5);
	vec3 l = normalize(vp.xyz / vp.w - lp.xyz / lp.w);
	float h = pow(max(0.0, dot(reflect(l, nn), e)), 50.0);
	gl_FragColor = vec4(0.75) * h + c;
}
