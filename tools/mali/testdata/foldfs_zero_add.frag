/* fold-fs-zeropair (fold-audit-fs item 3, probe p2): a mediump sum with a
 * constant pair of zeros of both signs, (0.0, -0.0). nir_opt_algebraic's
 * `fadd(a, 0.0)` and `fadd(a, -0.0)` each need one sign in both lanes of
 * the 16-bit pair, so Mesa keeps the sum (fused with the product into an
 * FMA.v2f16 by the FAU word 0x80000000). */
precision mediump float;
varying vec4 v_v;
varying vec4 v_w;
void main()
{
	gl_FragColor = (v_v * v_w) + vec4(1.5, 2.5, 0.0, -0.0);
}
