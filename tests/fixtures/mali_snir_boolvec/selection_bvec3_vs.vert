attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
attribute mediump vec4 a_in1;
attribute mediump vec4 a_in2;
varying mediump vec4 v_color;

void main()
{
    gl_Position = a_position;
	bool in0 = (a_in0.z > 0.0);
	bvec3 in1 = greaterThan(a_in1.yzx, vec3(0.0));
	bvec3 in2 = greaterThan(a_in2.wyz, vec3(0.0));
	bvec3 res = bvec3(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = vec3(res);
    v_color = color;
}
