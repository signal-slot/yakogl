/* dEQP-GLES2.functional.texture.vertex.2d.*: Vertex2DTextureCase (es2fVertexTextureTests.cpp) */
attribute highp vec2 a_position;
attribute highp vec2 a_texCoord;
uniform highp sampler2D u_texture;
uniform highp float u_lod;
varying mediump vec4 v_color;

void main()
{
    gl_Position = vec4(a_position, 0.0, 1.0);
    v_color = texture2DLod(u_texture, a_texCoord, u_lod);
}
