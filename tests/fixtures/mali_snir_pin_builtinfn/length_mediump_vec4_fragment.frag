varying mediump vec4 v_in0;

void main()
{
	mediump vec4 in0 = v_in0.yzwx;
	mediump float res = float(0.0);

	res = length(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = res;
	color = color * 0.10 + 0.50;
    gl_FragColor = color;
}
