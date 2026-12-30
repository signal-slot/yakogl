attribute highp vec4 vertex;
varying highp vec4 v;
varying highp vec4 w;
void main() {
gl_Position = vertex;
v = vertex.xyxy * 0.5 + 0.5;
w = vertex.yxyx * 0.5 + 0.5;
}
