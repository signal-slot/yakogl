attribute highp vec4 a_position;
attribute lowp vec4 a_in0;
attribute mediump vec4 a_in1;
attribute lowp vec4 a_in2;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	lowp float in0 = a_in0.z;
	lowp int in1 = int(a_in1.x);
	lowp float in2 = a_in2.y;
	lowp int res = int(0.0);

	res = (in0 + in2, in1 + in1);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = float(res);
	color = color * 0.50;
    v_color = color;
}
