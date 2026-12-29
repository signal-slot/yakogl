attribute highp vec4 a_position;
attribute highp vec4 a_in0;
attribute highp vec4 a_in1;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp ivec2 in0 = ivec2(a_in0.wy);
	highp int in1 = int(a_in1.x);
	highp ivec2 res = ivec2(0.0);

	res = in0;
	res -= in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = vec2(res);
	color = color * 0.05 + 0.50;
    v_color = color;
}
