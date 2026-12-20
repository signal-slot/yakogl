attribute highp vec4 a_position;
attribute lowp vec4 a_in0;
attribute lowp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	lowp vec2 in0 = a_in0.wy;
	lowp float in1 = a_in1.x;
	lowp vec2 res = vec2(0.0);

	res = max(in0, in1);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = res;
	color = color * 0.50 + 0.50;
    v_color = color;
}
