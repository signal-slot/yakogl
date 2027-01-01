attribute highp vec4 a_pos; varying highp vec4 vh; varying mediump vec4 vm;
void main() { vh = a_pos * 2.0; vm = a_pos.yxwz; gl_Position = a_pos; }
