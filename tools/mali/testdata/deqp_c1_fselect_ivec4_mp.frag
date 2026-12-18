varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	bool in0 = (v_in0.z > 0.0);
	mediump ivec4 in1 = ivec4(v_in1.wzyx);
	mediump ivec4 in2 = ivec4(v_in2.xwzy);
	mediump ivec4 res = ivec4(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
	color = color * 0.10 + 0.50;
    gl_FragColor = color;
}
