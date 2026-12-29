varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	mediump ivec2 in0 = ivec2(v_in0.wy);
	mediump int in1 = int(v_in1.x);
	mediump ivec2 res = ivec2(0.0);

	res = in0 / in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = vec2(res);
	color = color * 0.04 + 1.00;
    gl_FragColor = color;
}
