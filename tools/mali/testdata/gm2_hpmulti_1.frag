#version 100
/* gm2_hpmulti_1 (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; plan #367
 * proto-scene11-77c5): two look-ups in a mediump shader, at a highp varying
 * and at the varying plus a constant pair (TEX_MULTI at a highp computed
 * coordinate: bump fs 77c5's height-map taps). An original reduction, no
 * glmark2 text. */
precision mediump float;
uniform sampler2D s;
varying highp vec2 v_uv;
void main()
{
	gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + vec2(0.25, 0.0));
}
