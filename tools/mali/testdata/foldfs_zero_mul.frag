/* fold-fs-zeropair (fold-audit-fs item 2, probe p1): a mediump product by
 * a constant pair of zeros of both signs, (0.0, -0.0). nir_opt_algebraic's
 * `fmul(a, 0.0)` and `fmul(a, -0.0)` each need one sign in both lanes of
 * the 16-bit pair, so Mesa keeps the product (fused with the sum into an
 * FMA.v2f16 by the FAU word 0x80000000). */
precision mediump float;
varying vec4 v_v;
varying vec4 v_w;
void main()
{
	gl_FragColor = v_w + v_v * vec4(1.5, 2.5, 0.0, -0.0);
}
