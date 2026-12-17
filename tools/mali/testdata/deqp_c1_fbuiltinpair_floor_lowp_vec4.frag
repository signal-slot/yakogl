varying lowp vec4 v_in0;

void main()
{
	lowp vec4 in0 = v_in0.yzwx;
	lowp vec4 res = vec4(0.0);

	res = floor(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = res;
	color = color * 0.20 + 0.70;
    gl_FragColor = color;
}
