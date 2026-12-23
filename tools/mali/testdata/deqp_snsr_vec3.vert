#version 100
varying mediump vec4 v_color;
attribute mediump vec3 a_0;
attribute mediump vec3 a_16;
attribute mediump vec3 a_1;
attribute mediump vec3 a_17;
attribute mediump vec3 a_2;
attribute mediump vec3 a_18;
attribute mediump vec3 a_3;
attribute mediump vec3 a_19;
attribute mediump vec3 a_4;
attribute mediump vec3 a_20;
attribute mediump vec3 a_5;
attribute mediump vec3 a_21;
attribute mediump vec3 a_6;
attribute mediump vec3 a_22;
attribute mediump vec3 a_7;
attribute mediump vec3 a_23;
attribute mediump vec3 a_8;
attribute mediump vec3 a_24;
attribute mediump vec3 a_9;
attribute mediump vec3 a_25;
attribute mediump vec3 a_10;
attribute mediump vec3 a_26;
attribute mediump vec3 a_11;
attribute mediump vec3 a_27;
attribute mediump vec3 a_12;
attribute mediump vec3 a_28;
attribute mediump vec3 a_13;
attribute mediump vec3 a_29;
attribute mediump vec3 a_14;
attribute mediump vec3 a_30;
attribute mediump vec3 a_15;
attribute mediump vec3 a_31;

uniform mediump float u_A;

void main (void)
{
	mediump vec4 color = vec4(0.0);

	if (u_A != 0.0)
	{
		color += vec4(a_0.xyz, a_0.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_16.xyz, a_16.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_1.xyz, a_1.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_17.xyz, a_17.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_2.xyz, a_2.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_18.xyz, a_18.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_3.xyz, a_3.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_19.xyz, a_19.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_4.xyz, a_4.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_20.xyz, a_20.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_5.xyz, a_5.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_21.xyz, a_21.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_6.xyz, a_6.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_22.xyz, a_22.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_7.xyz, a_7.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_23.xyz, a_23.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_8.xyz, a_8.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_24.xyz, a_24.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_9.xyz, a_9.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_25.xyz, a_25.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_10.xyz, a_10.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_26.xyz, a_26.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_11.xyz, a_11.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_27.xyz, a_27.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_12.xyz, a_12.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_28.xyz, a_28.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_13.xyz, a_13.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_29.xyz, a_29.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_14.xyz, a_14.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_30.xyz, a_30.x);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_15.xyz, a_15.x);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_31.xyz, a_31.x);
	}

	v_color = color;
	gl_Position = color;
}
