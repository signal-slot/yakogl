/* gm2_refrtex_2 (tools/mali/drm_shim_ref.sh run --uniform-values, Mesa
 * 26.2.1; plan #508 study-tex-refract): a look-up at a projected varying
 * plus a refract() vector, and a second look-up whose coordinate reads the
 * first one's texel through that vector (TEX_MULTI, TEX_DEPENDENT).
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
	vec3 p = mc.xyz / mc.w + r;
	float d = texture2D(m0, p.st * 0.5 + 0.5).x;
	vec3 q = vp.xyz + r * d;
	gl_FragColor = texture2D(m1, q.st * 0.5 + 0.5);
}
