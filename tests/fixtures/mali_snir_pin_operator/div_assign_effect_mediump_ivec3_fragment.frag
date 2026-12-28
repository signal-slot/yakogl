varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	mediump ivec3 in0 = ivec3(v_in0.zxy);
	mediump ivec3 in1 = ivec3(v_in1.yzx);
	mediump ivec3 res = ivec3(0.0);

	res = in0;
	res /= in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = vec3(res);
	color = color * 0.04 + 1.00;
    gl_FragColor = color;
}
