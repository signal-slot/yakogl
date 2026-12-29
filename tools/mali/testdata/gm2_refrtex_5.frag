/* gm2_refrtex_5 (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1;
 * plan #557 refract-irindex): gm2_refrtex_1 with the ratio of refract() a
 * mediump uniform, so the shader NIR path builds refract's own body (its
 * `if (k < 0.0)`) ahead of the look-up statement it is grafted into.
 * An original reduction, no glmark2 text. */
precision mediump float;
uniform sampler2D m0;
uniform sampler2D m1;
uniform mediump float u;
varying vec3 vn;
varying vec4 vp;
varying vec4 mc;
void main()
{
	vec3 r = refract(normalize(-vp.xyz), normalize(vn), u);
	gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);
}
