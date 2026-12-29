varying highp vec4 v_in0;

void main()
{
	highp vec3 in0 = v_in0.zxy;
	highp vec3 res = vec3(0.0);

	res = radians(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = res;
	color = color * 25.00 + 0.50;
    gl_FragColor = color;
}
