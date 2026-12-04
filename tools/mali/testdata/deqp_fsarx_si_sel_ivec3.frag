varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	bool in0 = (v_in0.z > 0.0);
	mediump ivec3 in1 = ivec3(v_in1.yzx);
	mediump ivec3 in2 = ivec3(v_in2.wyz);
	mediump ivec3 res = ivec3(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = vec3(res);
	color = color * 0.10 + 0.50;
    gl_FragColor = color;
}
