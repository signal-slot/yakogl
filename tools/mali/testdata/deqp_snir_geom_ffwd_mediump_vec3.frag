varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	mediump vec3 res = faceforward(v_in0.zyw, v_in1.yxz, v_in2.wzy);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yzw = res;
	color = color * 0.50 + 0.50;
    gl_FragColor = color;
}
