attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	bvec4 in0 = greaterThan(a_in0.yzwx, vec4(0.0));
	bvec4 res = bvec4(0.0);

	res = not(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
    v_color = color;
}
