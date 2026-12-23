varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	mediump ivec4 in0 = ivec4(v_in0.yzwx);
	mediump ivec4 in1 = ivec4(v_in1.wzyx);
	mediump ivec4 res = ivec4(0.0);

	res = in0;
	res /= in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = vec4(res);
	color = color * 0.04 + 1.00;
    gl_FragColor = color;
}
