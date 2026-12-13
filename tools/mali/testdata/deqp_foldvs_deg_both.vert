attribute highp vec4 a_position;
attribute highp vec4 a_in0;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	highp vec2 in0 = a_in0.wy;
	highp vec2 res = vec2(0.0);

	res = vec2(degrees(in0.x), in0.y * (180.0 / 3.14159265));

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = res;
	color = color * 0.04 + 0.50;
    v_color = color;
}
