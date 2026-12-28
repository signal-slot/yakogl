attribute highp vec4 a_position;
attribute highp vec4 a_in0;
attribute highp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp vec4 in0 = a_in0.yzwx;
	highp vec4 in1 = a_in1.wzyx;
	highp float res = float(0.0);

	res = distance(in0, in1);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = res;
	color = color * 0.10 + 0.50;
    v_color = color;
}
