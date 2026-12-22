varying highp vec4 v_in0;

void main()
{
	highp vec4 in0 = v_in0.yzwx;
	highp vec4 res = vec4(0.0);

	res = acos(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = res;
    gl_FragColor = color;
}
