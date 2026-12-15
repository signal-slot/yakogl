#version 100
/* gm2_bumph_1 (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; plan #508
 * study-tex-bump): three height taps at a highp varying and a step in x and
 * in y, their two differences bending a mediump normal varying along two
 * other varyings, the bent normal written as it is (TEX_MULTI at a highp
 * coordinate beside a colour that reads other varyings, the first half of
 * bump fs 77c5's colour). An original reduction, no glmark2 text. */
precision mediump float;
uniform sampler2D s;
varying highp vec2 v_uv;
varying vec3 v_n;
varying vec3 v_t;
varying vec3 v_b;
void main()
{
	float c = texture2D(s, v_uv).x;
	float dx = texture2D(s, v_uv + vec2(0.000977, 0.0)).x - c;
	float dy = texture2D(s, v_uv + vec2(0.0, 0.000977)).x - c;
	vec3 bent = v_n - 13.0 * dx * v_t - 13.0 * dy * v_b;
	gl_FragColor = vec4(bent, 1.0);
}
