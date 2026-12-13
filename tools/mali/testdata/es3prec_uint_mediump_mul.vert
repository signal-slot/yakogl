#version 300 es
layout(location = 1) in highp uint a_in0;
layout(location = 2) in highp uint a_in1;
flat out mediump uint v_in0;
flat out mediump uint v_in1;
void main()
{
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    v_in0 = a_in0;
    v_in1 = a_in1;
}
