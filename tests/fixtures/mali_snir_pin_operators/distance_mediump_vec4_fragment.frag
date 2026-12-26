varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	mediump vec4 in0 = v_in0.yzwx;
	mediump vec4 in1 = v_in1.wzyx;
	mediump float res = float(0.0);

	res = distance(in0, in1);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = res;
	color = color * 0.10 + 0.50;
    gl_FragColor = color;
}
