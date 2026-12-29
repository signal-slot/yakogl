varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	lowp int in0 = int(v_in0.z);
	lowp int in1 = int(v_in1.x);
	lowp int res = int(0.0);

	res = in0 -= in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = float(res);
	color = color * 0.05 + 0.50;
    gl_FragColor = color;
}
