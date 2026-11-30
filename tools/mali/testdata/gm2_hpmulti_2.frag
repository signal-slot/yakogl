#version 100
/* gm2_hpmulti_2 (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; plan #367
 * proto-scene11-77c5): a height map's three taps in a mediump shader, at a
 * highp varying and at the varying plus a step in x and in y, one lane of
 * each texel, the two differences written (TEX_MULTI at a highp computed
 * coordinate, the shape of bump fs 77c5's first lines). An original
 * reduction, no glmark2 text. */
precision mediump float;
uniform sampler2D s;
varying highp vec2 v_uv;
void main()
{
	float h = texture2D(s, v_uv).x;
	float hx = texture2D(s, v_uv + vec2(0.125, 0.0)).x;
	float hy = texture2D(s, v_uv + vec2(0.0, 0.125)).x;
	gl_FragColor = vec4(hx - h, hy - h, 0.0, 1.0);
}
