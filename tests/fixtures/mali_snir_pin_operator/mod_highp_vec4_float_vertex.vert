attribute highp vec4 a_position;
attribute highp vec4 a_in0;
attribute highp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp vec4 in0 = a_in0.yzwx;
	highp float in1 = a_in1.x;
	highp vec4 res = vec4(0.0);

	res = mod(in0, in1);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = res;
	color = color * 0.50 + 0.50;
    v_color = color;
}
