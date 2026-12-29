attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
attribute mediump vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	lowp int in0 = int(a_in0.z);
	lowp ivec4 in1 = ivec4(a_in1.wzyx);
	lowp ivec4 res = ivec4(0.0);

	res = in0 + in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
	color = color * 0.10 + 0.50;
    v_color = color;
}
