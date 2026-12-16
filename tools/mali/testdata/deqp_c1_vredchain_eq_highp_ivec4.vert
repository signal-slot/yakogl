attribute highp vec4 a_position;
attribute highp vec4 a_in0;
attribute highp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp ivec4 in0 = ivec4(a_in0.yzwx);
	highp ivec4 in1 = ivec4(a_in1.wzyx);
	bool res = bool(0.0);

	res = in0 == in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = float(res);
    v_color = color;
}
