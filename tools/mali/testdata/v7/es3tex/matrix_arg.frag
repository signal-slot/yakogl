#version 300 es
// a matrix product inside a look-up's argument (dEQP-GLES3 texture.units)
layout(location = 0) out mediump vec4 o_color;
uniform highp sampler2D u_sampler0;
uniform highp samplerCube u_sampler1;
uniform highp sampler2DArray u_sampler2;
uniform highp sampler3D u_sampler3;
uniform highp mat4 u_trans0;
uniform highp mat4 u_trans1;
uniform highp mat4 u_trans2;
uniform highp mat4 u_trans3;
uniform highp vec4 u_texScale0;
uniform highp vec4 u_texScale1;
uniform highp vec4 u_texScale2;
uniform highp vec4 u_texScale3;
uniform highp vec4 u_texBias0;
uniform highp vec4 u_texBias1;
uniform highp vec4 u_texBias2;
uniform highp vec4 u_texBias3;
in highp vec2 v_coord;

void main (void)
{
    mediump vec4 color = vec4(0.0);
	color += (1.0/4.0)*(vec4(texture(u_sampler0, vec2(u_trans0*vec4(v_coord, 1.0, 1.0))))*u_texScale0 + u_texBias0);
	color += (1.0/4.0)*(vec4(texture(u_sampler1, vec3(u_trans1*vec4(v_coord, 1.0, 1.0))))*u_texScale1 + u_texBias1);
	color += (1.0/4.0)*(vec4(texture(u_sampler2, vec3(u_trans2*vec4(v_coord, 1.0, 1.0))))*u_texScale2 + u_texBias2);
	color += (1.0/4.0)*(vec4(texture(u_sampler3, vec3(u_trans3*vec4(v_coord, 1.0, 1.0))))*u_texScale3 + u_texBias3);
    o_color = color;
}
