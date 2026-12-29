varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	bool in0 = (v_in0.z > 0.0);
	bvec4 in1 = greaterThan(v_in1.wzyx, vec4(0.0));
	bvec4 in2 = greaterThan(v_in2.xwzy, vec4(0.0));
	bvec4 res = bvec4(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
    gl_FragColor = color;
}
