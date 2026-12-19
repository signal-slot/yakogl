varying highp vec4 v_in0;
uniform highp vec2 u_in0;

void main()
{
	highp vec2 in0 = v_in0.zw;
	highp vec2 res = vec2(0.0);

	res = degrees(u_in0) + in0 * vec2(57.295776);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xy = res;
	color = color * 0.04 + 0.50;
    gl_FragColor = color;
}
