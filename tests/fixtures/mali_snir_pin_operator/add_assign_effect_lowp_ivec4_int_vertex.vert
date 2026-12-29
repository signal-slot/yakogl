attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
attribute mediump vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	lowp ivec4 in0 = ivec4(a_in0.yzwx);
	lowp int in1 = int(a_in1.x);
	lowp ivec4 res = ivec4(0.0);

	res = in0;
	res += in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
	color = color * 0.05 + 0.50;
    v_color = color;
}
