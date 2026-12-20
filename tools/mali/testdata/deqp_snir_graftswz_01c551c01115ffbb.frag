varying lowp vec4 v_in0;
varying lowp vec4 v_in1;
varying lowp vec4 v_in2;

void main()
{
	lowp vec3 in0 = v_in0.zxy;
	lowp vec3 in1 = v_in1.yzx;
	lowp vec3 in2 = v_in2.wyz;
	lowp vec3 res = vec3(0.0);

	res = smoothstep(in0, in1, in2);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyz = res;
	color = color * 0.50 + 0.50;
    gl_FragColor = color;
}
