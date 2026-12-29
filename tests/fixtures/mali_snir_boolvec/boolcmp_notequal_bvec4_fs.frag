varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	bvec4 in0 = greaterThan(v_in0.yzwx, vec4(0.0));
	bvec4 in1 = greaterThan(v_in1.wzyx, vec4(0.0));
	bvec4 res = bvec4(0.0);

	res = notEqual(in0, in1);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
    gl_FragColor = color;
}
