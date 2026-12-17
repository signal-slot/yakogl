varying lowp vec4 v_in0;

void main()
{
	lowp vec3 in0 = v_in0.zxy;
	lowp vec3 res = vec3(0.0);

	res = floor(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = res;
	color = color * 0.20 + 0.70;
    gl_FragColor = color;
}
