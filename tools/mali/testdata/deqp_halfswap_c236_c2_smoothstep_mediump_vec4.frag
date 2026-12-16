varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	mediump vec4 in0 = v_in0.yzwx;
	mediump vec4 in1 = v_in1.wzyx;
	mediump vec4 in2 = v_in2.xwzy;
	mediump vec4 res = vec4(0.0);

	res = smoothstep(in0, in1, in2);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = res;
	color = color * 0.50 + 0.50;
    gl_FragColor = color;
}
