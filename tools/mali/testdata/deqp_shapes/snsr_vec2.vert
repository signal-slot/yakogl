#version 100
varying mediump vec4 v_color;
attribute mediump vec2 a_0;
attribute mediump vec2 a_16;
attribute mediump vec2 a_1;
attribute mediump vec2 a_17;
attribute mediump vec2 a_2;
attribute mediump vec2 a_18;
attribute mediump vec2 a_3;
attribute mediump vec2 a_19;
attribute mediump vec2 a_4;
attribute mediump vec2 a_20;
attribute mediump vec2 a_5;
attribute mediump vec2 a_21;
attribute mediump vec2 a_6;
attribute mediump vec2 a_22;
attribute mediump vec2 a_7;
attribute mediump vec2 a_23;
attribute mediump vec2 a_8;
attribute mediump vec2 a_24;
attribute mediump vec2 a_9;
attribute mediump vec2 a_25;
attribute mediump vec2 a_10;
attribute mediump vec2 a_26;
attribute mediump vec2 a_11;
attribute mediump vec2 a_27;
attribute mediump vec2 a_12;
attribute mediump vec2 a_28;
attribute mediump vec2 a_13;
attribute mediump vec2 a_29;
attribute mediump vec2 a_14;
attribute mediump vec2 a_30;
attribute mediump vec2 a_15;
attribute mediump vec2 a_31;

uniform mediump float u_A;

void main (void)
{
	mediump vec4 color = vec4(0.0);

	if (u_A != 0.0)
	{
		color += vec4(a_0.xy, a_0.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_16.xy, a_16.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_1.xy, a_1.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_17.xy, a_17.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_2.xy, a_2.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_18.xy, a_18.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_3.xy, a_3.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_19.xy, a_19.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_4.xy, a_4.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_20.xy, a_20.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_5.xy, a_5.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_21.xy, a_21.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_6.xy, a_6.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_22.xy, a_22.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_7.xy, a_7.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_23.xy, a_23.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_8.xy, a_8.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_24.xy, a_24.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_9.xy, a_9.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_25.xy, a_25.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_10.xy, a_10.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_26.xy, a_26.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_11.xy, a_11.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_27.xy, a_27.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_12.xy, a_12.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_28.xy, a_28.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_13.xy, a_13.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_29.xy, a_29.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_14.xy, a_14.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_30.xy, a_30.yx);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_15.xy, a_15.yx);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_31.xy, a_31.yx);
	}

	v_color = color;
	gl_Position = color;
}
