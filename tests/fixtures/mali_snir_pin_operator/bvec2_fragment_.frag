varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	bool in0 = (v_in0.z > 0.0);
	bvec2 in1 = greaterThan(v_in1.yx, vec2(0.0));
	bvec2 in2 = greaterThan(v_in2.zy, vec2(0.0));
	bvec2 res = bvec2(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = vec2(res);
    gl_FragColor = color;
}
