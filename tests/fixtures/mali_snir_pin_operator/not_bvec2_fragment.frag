varying mediump vec4 v_in0;

void main()
{
	bvec2 in0 = greaterThan(v_in0.wy, vec2(0.0));
	bvec2 res = bvec2(0.0);

	res = not(in0);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = vec2(res);
    gl_FragColor = color;
}
