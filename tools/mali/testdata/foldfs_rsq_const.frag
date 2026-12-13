/* fold-fs-rsq16 (fold-audit-fs item 4): inversesqrt of a mediump constant
 * lane beside a uniform's. Mesa rounds 1.2 to the half 0x3ccd before
 * nir_opt_constant_folding's frsq, which gives 0x3b4d; the fp32 1.2 would
 * give 0x3b4e. fsarith_77_vtransc with 1.2 for 1.0, both lanes read. */
precision mediump float;
uniform vec4 u_v;
void main()
{
	vec3 s = sin(u_v.xyz);
	vec2 r = inversesqrt(vec2(1.2, u_v.w));
	gl_FragColor = vec4(s, r.x * r.y);
}
