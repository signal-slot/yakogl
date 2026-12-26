attribute highp vec4 a_position;
attribute highp vec4 a_in0;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp ivec2 in0 = ivec2(a_in0.wy);
	highp ivec2 res = ivec2(0.0);

	res = in0++;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = vec2(res);
	color = color * 0.10 + 0.50;
    v_color = color;
}
