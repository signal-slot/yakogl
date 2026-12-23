varying mediump vec4 v_in0;

void main()
{
	mediump float in0 = v_in0.z;
	mediump float res = float(0.0);

	res = radians(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = res;
	color = color * 25.00 + 0.50;
    gl_FragColor = color;
}
