#version 100
/* gm2_bumph_3 (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; plan #508
 * study-tex-bump): gm2_bumph_2 with a Blinn-Phong highlight, a clamped dot
 * with a constant half vector raised to a constant power, both terms summed
 * over the constant base: the whole of bump fs 77c5's form (three taps at a
 * highp coordinate, a bent and normalised normal, Lambert and specular
 * terms by constant colours, the highlight's colour a product of two
 * constants). An original reduction, no glmark2 text. */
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
	vec3 bent = normalize(v_n - 13.0 * dx * v_t - 13.0 * dy * v_b);
	float lam = max(dot(bent, normalize(vec3(2.0, 2.0, 1.0))), 0.0);
	float hl = pow(max(dot(bent, normalize(vec3(0.408248, 0.408248, 0.816497))), 0.0), 100.0);
	gl_FragColor = vec4(0.1, 0.1, 0.1, 1.0) + vec4(0.2, 0.2, 0.2, 1.0) * vec4(0.8, 0.8, 0.8, 1.0) * hl
		+ vec4(0.8, 0.8, 0.8, 1.0) * lam;
}
