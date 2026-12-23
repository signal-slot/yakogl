varying mediump vec4 v_in0;
varying mediump vec4 v_in1;

void main()
{
	lowp ivec3 in0 = ivec3(v_in0.zxy);
	lowp int in1 = int(v_in1.x);
	lowp ivec3 res = ivec3(0.0);

	res = in0 / in1;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = vec3(res);
	color = color * 0.04 + 1.00;
    gl_FragColor = color;
}
