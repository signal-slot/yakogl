attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
attribute mediump vec4 a_in1;
attribute mediump vec4 a_in2;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	mediump vec2 in0 = a_in0.wy;
	mediump vec2 in1 = a_in1.yx;
	mediump vec2 in2 = a_in2.zy;
	mediump vec2 res = vec2(0.0);

	res = faceforward(in0, in1, in2);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = res;
	color = color * 0.50 + 0.50;
    v_color = color;
}
