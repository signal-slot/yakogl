attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
attribute mediump vec4 a_in1;
attribute mediump vec4 a_in2;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	bool in0 = (a_in0.z > 0.0);
	bvec4 in1 = greaterThan(a_in1.wzyx, vec4(0.0));
	bvec4 in2 = greaterThan(a_in2.xwzy, vec4(0.0));
	bvec4 res = bvec4(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
    v_color = color;
}
