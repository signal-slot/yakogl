attribute highp vec4 a_position;
attribute highp vec4 a_in0;
attribute highp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp int in0 = int(a_in0.z);
	highp ivec4 in1 = ivec4(a_in1.wzyx);
	highp ivec4 res = ivec4(0.0);

	res = in0 / in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
	color = color * 0.04 + 1.00;
    v_color = color;
}
